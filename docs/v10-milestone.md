# v0.10 professional workbook editing (development in progress)

## Recoverable local persistence

Browser-local saves use a single IndexedDB transaction per application path
and store the last explicit Save separately from a debounced recovery draft.
Older localStorage documents are read when no IndexedDB baseline exists and
are retained unchanged; an explicit save migrates the current document.
On reload the saved baseline opens and the File ribbon offers recovery or
discard of a draft. Saving or discarding a recovery draft requires explicit
confirmation if it has not been recovered. An aborted write leaves the saved
baseline intact; the UI offers Download workbook. A stale tab cannot overwrite
a changed record. There is no server sync; clearing browser site data removes
local snapshots. A recovery draft is best effort and is not a replacement for
downloads or explicit saves. The engine's per-sheet, workbook, and encoded
document size limits remain unchanged.

## Professional number display

Existing style words retain their meaning. Accounting, scientific, time and
elapsed-time display, and bounded custom decimal precision (0–6 places) for
numbers, grouping, percentages and dollar amounts are supported. Formatting is
display-only, not a change to raw formulas or numeric values. Negative or
out-of-range day serials display as the original numeric value. XLSX maps
the supported formats to standard built-in IDs or exact custom codes; equivalent
basic codes canonicalize on import. Arbitrary format languages, locales and
exact accounting alignment are not yet supported.

## Workbook-wide find and replace

The Data ribbon's All worksheets checkbox searches raw occupied inputs in
worksheet order, wraps at the current cell, and moves to a match on another
sheet. It does not search rendered formula results. Replace validates all
sheets before committing a single undoable workbook action; validation or
size errors leave every worksheet unchanged. Desktop equivalents are
`find-book` and `replace-book`. Existing active-sheet operations are unchanged.

## Formula auditing

Trace precedents lists direct lexical references to the selected committed
formula, including cross-worksheet ranges and named references. Select a
reference chip to navigate to it. Evaluate formula uses a read-only recorder
on the actual evaluator with its existing work/depth budgets, showing
subexpressions and intermediate values in calculation order. It omits
unevaluated lazy branches. Only the selected formula's steps are recorded;
referenced formulas are evaluated normally. Display is bounded to 128 steps
and 256 bytes per expression/value with explicit truncation. A spill-derived
cached result or an early error can have no individual steps; the final
result is still shown. Normal evaluation does not allocate a trace.
