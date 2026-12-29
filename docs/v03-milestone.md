# Everyday spreadsheet milestone (v0.3 development target)

Issue #11. One coherent PR, tested before merge. **Do not create a new release
or tag before v1.0.** The existing v0.2 downloads remain unchanged; deploy the
web milestone through the established Pages workflow after all checks pass.

## Acceptance checklist

- [x] Range editing in browser: selection, clipboard/cut/paste, drag fill,
  structural axes and reference repair, column resizing, keyboard shortcuts.
- [x] Formatting: sparse formats, font/weight/size/colors/borders/alignment/
  wrap, merges, numeric/date/currency/percentage display, conditional fills.
- [x] Formula ergonomics: mixed/absolute anchors, comparisons, typed
  expressions, lazy IF, SUMIF/COUNTIF, exact XLOOKUP, text/date functions,
  autocomplete. No external execution.
- [x] Data tools: stable sort, bounded exact-value filter, freeze, find/replace,
  validation dropdowns; shared model/history/persistence.
- [x] XLSX: bounded standard OOXML interchange for supported worksheets,
  formulas, formats and charts; independent example interoperability.
- [x] Editable live column/bar/line/pie/scatter charts and both examples.
- [x] Practical desktop parity: in-app clipboard, range editing, geometry,
  native worksheet commands and chart previews. The web remains ahead for
  system clipboard, native font faces/italic, dropdown menus and autocomplete.
  Legacy mobile v1 remains safely limited rather than discarding data.
- [ ] Final exact-tree local regression, CI, rebase merge, verify main deploy
  and live checks. No new downloadable release/tag.

## Architecture notes

Use the shared sparse workbook for semantic edits and history rather than
duplicating formulas in JS. Formatting/width/freeze/validation/chart metadata
needs bounded portable persistence and atomic history (v3 codec with explicit
migration; consider keeping v2 output for purely v2 documents so older clients
never silently discard data). A new metadata format must be validated before
replacing the live workbook. Existing mobile v1 compatibility remains explicit,
not a claim of parity. Keep rendering virtualization and calculation cache
independent; avoid per-cell allocation proportional to the full grid. Choose
XLSX compression/XML dependencies based on WASM/native portability, license,
security, size and bounded expansion.

## Checkpoint (Dec 28, 6:22 PM PST)

Anchored/mixed formulas, atomic batch edits, rectangle copy, overlap-safe fill,
browser range selection/TSV clipboard with real keyboard test, drag fill,
structural axes and cross-sheet reference rewriting are implemented and tested
locally. Core coverage 1328/1355 lines, 373/394 branches; WASM 499/499 lines,
44/44 branches. All five existing mutation faults killed. No CI/merge claim
until the rest of the milestone is ready. Next: complete range semantics and
persistent worksheet styles/geometry; then formula/data tools, XLSX/charts, demos.

## Checkpoint (Dec 28, 6:33 PM PST)

Sparse shared cell styles (bold/italic/underline, font/size, foreground/fill,
borders, alignment, wrap, number/currency/percent/Excel-serial dates) and
column geometry now participate in undo/redo and row/column edits. Styles
and values copy/fill atomically; clearing contents keeps formatting. Browser
column resize supports the header drag handle or numerical width field; sparse
variable row geometry fits large fonts and wrapped rows without allocating
a million rows. Conditional numeric fill rules use actual calculated values
and persist, move with structural axis edits, and support undo/clear.
V3 workbook codec validates these fields, and plain workbooks remain v2. Browser
saves use a separate v3 key while retaining legacy v1/v2 read paths.
Core coverage 1749/1785 lines, 476/518 branches; workbook 376/386 lines,
34/36 branches; WASM 748/748 lines and 74/74 branches. Existing five mutation
faults killed. Remaining editing/formatting work: merged cells and reference-
preserving cut across sheets, plus further desktop presentation parity. Then
typed formulas, data tools, XLSX/charts and examples. No downloadable release.

## Checkpoint (Dec 28, 6:39 PM PST)

Merged rectangles are sparse, undoable, persisted in v3, and rendered with
clipped row/column spans. Non-anchor data is never silently discarded; merging
requires it to be empty. Copy/cut transfers complete merged ranges and their
formatting. Cross-sheet cut rewrites external dependents and preserves the
moved formulas' references to the original sheet, including absolute anchors.
Whole referenced ranges move; a cut that would split a range into a disjoint
union is explicitly rejected without changing the workbook. Coverage
2212/2257 lines, 601/640 branches; WASM 849/849 and 78/78. Four targeted real
browser tests passed; all five mutation faults killed. No PR merge/release yet.

## Checkpoint (Dec 28, 6:43 PM PST)

Shared formulas now return typed numbers, booleans and text, support comparison
operators and concatenation, and evaluate IF lazily (only chosen dependencies).
SUMIF/COUNTIF support numeric/text criteria and comparison operators;
XLOOKUP supports exact one-dimensional lookup with optional not-found result.
LEN/UPPER/LOWER/TRIM/LEFT/RIGHT/MID/CONCAT and DATE/YEAR/MONTH/DAY/DAYS
use bounded deterministic operations. Date serials follow the 1900 system,
including the historic serial-60 convention. Function suggestions appear
during formula input and accept with Tab. Scope is not full Excel formula
parity: wildcard criteria, approximate lookup, macros and volatile functions
are not implemented. Reworked the original arithmetic mutation without
weakening it; added four mutations for conditional branch, criteria, lookup,
cut-reference offset (9/9 killed). Workspace tests and clippy passed; core
2620/2674 lines, 722/774 branches. Both browser roots 26/26.
Release benchmark: 64 vs 131072 recalculations, unchanged digest
273d84c39ced23ef; 5.49–5.69 ms incremental vs 86.28–87.69 ms cold.
Next: sort/filter/freeze panes/find-replace/validation, then XLSX/chart/demo
work, desktop model/UI parity where practical. No release or merge yet.

## Checkpoint (Dec 28, 6:52 PM PST)

Data tools: stable direction-aware row sorting with values/styles and
relative formulas, raw-input find with wrap and atomic replace all, bounded
exact-value table filter with visible header and live recalculation, freeze
panes (up to 16 rows/8 columns, clipped for narrow viewports), and validated
list dropdowns. The shared model persists freeze/filter/validation in v3,
applies validation to all edits, translates structural changes, and copies
or moves complete validation ranges. Filter/sort use a shared operation
work budget; a later expensive filter formula visibly pauses filtering.
Browser tests 30/30 at root and Pages; coverage 3045/3118 core lines,
833/910 branches, WASM 1069/1069 and 110/110; 12/12 mutation faults killed.
Next: persistent editable charts and examples, then XLSX interoperability.
Investigated ZIP/XML crates: use a narrowly featured portable ZIP dependency
and a streaming XML parser, bounded decompression and strict package
relationships, with explicit unsupported-feature behavior. No new release.

## Chart model checkpoint (Dec 28, 6:53 PM PST)

Added bounded, editable v3 chart specs and typed live data model: selected
table with header and first x/category column, numeric series with absent or
nonnumeric values represented as gaps. Five chart type codes, undo, structural
range repair, cross-sheet cut of complete chart sources; partial referenced
moves rejected. Core/codec tests and coverage passed (3196/3269 lines,
880/950 branches). Browser chart UI and WASM data API **not yet implemented**.
Next implement chart list/editor and accessible SVG rendering with live updates,
then independent XLSX interchange and sample budget/sales dashboard. No release.

## Checkpoint (Dec 28, 7:03 PM PST)

Five accessible live chart types are now rendered/editable/undoable in the
browser (column, bar, line, pie, scatter). Added original household budget and
sales dashboard examples with cross-sheet formulas, charts, validation,
formatting and live recalculation. Browser cases for all five types, offline
persistence and both examples passed.

The first XLSX interchange slice now supports ordinary multi-sheet workbooks,
raw formulas, numbers, booleans, shared/inline rich text, literal strings,
and atomic import failure. Bounded ZIP/XML parsing rejects unsafe package
paths, external relationships, macros, entities and excessive expanded sizes.
The browser uses the same Rust codec; exported XLSX was independently opened
by LibreOffice Calc (recalculated total 131), and a LibreOffice-created XLSX
was read back (total 131). Targeted real browser XLSX/ chart/ example tests 3/3.
**Presentation-rich XLSX is not finished**: styles, widths, merged cells,
freeze/filter/validation/conditional formatting and chart OOXML still need
implementation; unsupported presentation is rejected instead of lost.
ZIP 9.10.1 carried unconditional WASM JS glue imports, incompatible with
the raw browser ABI. Pinned 9.0.5, the latest compatible version before that
dependency change; local advisory DB shows all zip advisories patched at
9.0.5, cargo audit found no vulnerabilities (existing ttf-parser warning only),
and built WASM imports are empty. quick-xml 0.43.0, no default features.
New XLSX crate coverage first measurement 570/610 lines (93.44%), 118/168
branches (70.24%); initial floors 93/70 added without lowering existing floors.
Raise XLSX branch coverage substantially with presentation and malicious/
corrupted fixture tests before opening PR; target >=85% branches, >=95% lines.
Next: XLSX presentation interoperability and fuller independent fixtures,
then desktop parity/review, complete all exact-head CI. No new release.

## Checkpoint (Dec 28, 7:13 PM PST)

Rich standard XLSX writes/reads sparse style words, column widths, merges,
freeze panes, exact-value filter, conditional numeric fills, inline validation
lists and all five chart types with standard DrawingML references/caches.
Both original example documents roundtrip through the Rust codec, then were
independently opened/resaved by LibreOffice and reopened by Cellweave.
Budget D11=319.5; Dashboard B4=1350, D11=6492; chart colors and sources
retained. Nested XLOOKUP/CONCAT future-function prefixes are translated only
at function boundaries and tested against stale caches and quoted literals.
Targeted browser plain/rich XLSX tests 2/2. XLSX coverage now 1783/1832
lines (97.33%) and 352/390 branches (90.26%); increased its floors to 97/90.
All workspace coverage gates pass without changing existing floors;
native desktop 559/569 lines, 96/96 branches; WASM 1212/1212 and 118/118.
Cargo audit passed (only existing ttf-parser maintenance warning).

Native desktop now has explicit XLSX import/export menu buttons, shortcuts,
--open support and safe bounded binary import/atomic save, plus rendering
of supported numeric display, foreground/fill/borders/underline/alignment
and conditional fill. Ten model tests passed; native release clippy passed.
Web remains the feature-complete leading UI; native width geometry, range
editing, chart gallery and other presentation controls are not yet on par.
Native release build and smoke/offscreen GPU checks are running, then full
34-case root and Pages browser suites. Exact real-world compatibility limits
documented in docs/xlsx.md. Next: verify those runs, finish practical native
editing/rendering parity and final code/test review, then open the cohesive
PR and deploy only after exact passing checks. No release/new tag.


## Checkpoint (Dec 28, 7:23 PM PST)

Both complete browser regressions passed 34/34 before native refinement.
Native raw-wgpu editor now supports range drag and Shift+arrows, snapshot
in-app clipboard and reference-preserving cut, single-transaction fill and
column resizing, sparse variable geometry, frozen and filtered views,
wrapped/merged cell rendering, worksheet command dialog and all five live
chart previews. Native tools delegate to shared workbook transactions;
no new runtime dependencies. Native model 16 tests, full workspace
coverage and mutation gates maintained, 12/12 mutants killed. Native
release GPU smoke on Omarchy verified all five plot-region hashes change
with their cells, deterministic identical redraw, and cross-sheet formula
pixel changes; headless digest unchanged. Final native filter-paused status
unit tested. Re-run browser regressions after shared copy refactor and
verify all exact-tree gates before opening/merging the one PR. No release.

## Final visual review (Dec 28, 7:31 PM PST)

The initial stacked toolbars left the worksheet below the fold on a
390×844 touch viewport (grid y=1007 px). Consolidated into keyboard-accessible
File/Edit/Format/Data ribbon, quick Save/Undo/Redo/Charts, one scrollable
panel on narrow screens, and status feedback directly above the grid.
The same styled household budget now starts at y=334 px on that phone
viewport, with 489 px of worksheet visible; desktop y=270 versus 402 px.
Added range-address selection and explicit in-app Copy/Cut/Paste/Clear actions
for touch users, without requiring keyboard shortcuts or clipboard permission.
Both full browser roots passed **36/36** including real touchscreen-emulated
range editing and the viewport-position assertion. Native exact-build
formula and chart GPU smoke passed. Seven paired uninstrumented v0.2/v0.3
benchmark samples preserve identical calculation digests and 64/131072
root counts; see benchmarks.md for timing/size tradeoffs. All changes
remain in PR #12; final exact-head hosted checks must pass before merge.
