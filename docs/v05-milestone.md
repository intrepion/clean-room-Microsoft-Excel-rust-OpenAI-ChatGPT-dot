# v0.5: professional workbook editing

## Formula fidelity

The shared Rust engine now supports the following functions in every client that
uses the shared engine. The web editor provides function completion and
argument hints, including dotted names such as `STDEV.S`.

| Family | Functions |
|---|---|
| Math | ABS, INT, ROUND, ROUNDUP, ROUNDDOWN, MOD, POWER, SQRT |
| Statistics | MEDIAN, STDEV.S/STDEV, STDEV.P/STDEVP, VAR.S/VAR, VAR.P/VARP, COUNTA, COUNTBLANK, SUMPRODUCT |
| Logic and errors | AND, OR, NOT, IFERROR, IFNA, NA |
| Text | SUBSTITUTE, FIND, SEARCH, TEXTJOIN |
| Calendar | EDATE, EOMONTH, WEEKDAY |
| Finance | PMT, PV, FV, NPV |
| Lookup | VLOOKUP, HLOOKUP |

Formulas use IEEE-754 binary floating-point numbers rather than arbitrary
precision decimals. Statistics use centered variance accumulation and bounded
range arguments. Numeric-only statistics ignore text and logical values;
SUMPRODUCT treats nonnumeric entries as zero. This is a supported subset,
not complete Excel implicit-coercion compatibility. Scalar range/array inputs
are bounded by the existing shared evaluation and spill budgets.

Error fallbacks evaluate lazily; resource-limit and cyclic-reference errors
cannot be hidden by IFERROR. SEARCH supports single-character and multi-character
wildcards, plus tilde escapes, within the same work budget; FIND is literal and
case-sensitive. Character positions are Unicode scalar positions (not UTF-16
code units). VLOOKUP/HLOOKUP support exact and next-smaller matches using the
existing ASCII-case-insensitive comparison; wildcard lookups and locale-specific
collation are not implemented. Approximate lookup selects the largest eligible
key and last equal key. Calendar calculations follow the existing 1900 serial
system, including the historical fictional leap day. No volatile clock functions
are introduced; this maintains deterministic offline recalculation.

Newer XLSX function names use the published [MS-XLSX future-function convention](https://learn.microsoft.com/en-us/openspecs/office_standards/ms-xlsx/5d1b6d44-6fc1-4ecd-8fef-0b27406cc2bf).
Formula text and results are verified by a round-trip regression (including
quoted text and nested functions). This is not a claim that every Excel function
or coercion case is supported.

## Worksheet layout

The Format ribbon's **Worksheet layout** dialog sets explicit row heights or
restores automatic height, hides or shows logical row/column ranges, and creates,
expands, collapses or removes flat nonoverlapping outline groups. It works with
hidden labels; e.g. enter column `B` even when B is not visible. Manual hiding,
collapsed groups and filtering are independent. Layout changes are undoable and
do not alter calculation, values or cell addresses. The virtual grid skips hidden
axes, including keyboard movement, while preserving its bounded DOM. At least one
column must remain visible. The native desktop command palette supports
`height 60`, `auto-height`, `hide-rows`/`show-rows`,
`hide-cols`/`show-cols`, `group-rows`/`collapse-rows`/`ungroup-rows`
and equivalent column commands on the current selection. The group command
also expands an existing group.

Workbook JSON version 5 persists height, manual visibility and exact group
boundaries; v1–v4 remain readable. Standard XLSX row heights (points), column
widths (characters), hidden flags and one-level outlines are supported.
Contiguous expanded groups may coalesce on XLSX import; a collapsed group's
individual manual hides and manually hidden rows inside an auto-filter's data
range cannot always be distinguished from group/filter visibility in standard
worksheet metadata. JSON preserves these distinctions. Nested Excel outlines
are not supported.

## Numeric and date validation

Data → **Numeric / date validation** adds an inclusive range check for whole
numbers, decimals, or integer 1900-system date serials. Blank cells are
allowed, as with list validation. Formula inputs are intentionally rejected in
these constrained cells; rules validate raw inputs before committing any
transaction. Use Date number formatting to display serials as calendar dates.
The native tool equivalent is `validate-number whole 0 100`,
`validate-number decimal 0.5 9.25` or `validate-number date 45292 45657`.
Validation follows copied/moved ranges and structural edits and persists in
v5 workbook JSON and standard XLSX whole/decimal/date "between" rules with
numeric constant bounds. Formula bounds and other XLSX validation operators
remain unsupported.

## Conditional formatting and table workflow

The Format ribbon supports text contains, duplicate values, two-color
numeric scales and numeric data bars with explicit low/high bounds. Rules
update on recalculation, survive undo and copy/move, and use bounded duplicate
ranges (256 cells per rule; at most 64 richer rules per sheet). Legacy numeric
fill rules take precedence over rich fill rules; within each kind the last
matching rule wins. Bars are visual overlays, independent of cell values.
The native command palette and raw-wgpu renderer support the same features.

Standard XLSX duplicate/contains-text differential fills, explicit numeric
two-color scales and data bars are exported/imported. Text matching is
ASCII-case-insensitive and literal (wildcards are escaped in exported sheet
formulas). Three-color scales, percentile/automatic endpoints, icons, nested
rule formulas and exact formatting priority for arbitrary foreign mixed rules
are not supported. Excel/Calc may style the presentation differently. We
validate the supported rule forms and preserve the portable JSON model.

**Data → Tables → Sort / filter** chooses a table's named header, sorts only
data rows, keeps headers and totals, and supports equality and numeric filters.
The current table filter follows appended rows; a sheet has one active filter.
Use Clear table filter to clear the selected table's filter. This is a
worksheet auto-filter, not a claim to support independently filtered multiple
Excel tables on the same sheet.

## Original Harborlight example

The Operations planner provides a four-sheet fictional business workbook:
Overview, Cash Plan, Inventory and Assumptions. It includes a 12-month
forecast, an editable 24-month loan, 36 SKU records in a structured table,
financial and statistical formulas, cross-sheet dashboard, charts,
row/column layout, numeric validation and richer condition types.
`scripts/generate-professional-example.py` recreates it from deterministic
synthetic inputs. Default annual sales are 173,100, inventory value 7,523,
18 reorder SKUs (132 units), monthly payment 531.85 and year-end cash
61,577.832123603. Independent LibreOffice CSV calculation matched the
overview's eight reported metrics (including NPV 34,552.72 and sample
sales standard deviation 3,229.73). This is calculation interoperability
evidence, not an Excel-rendering certification.
